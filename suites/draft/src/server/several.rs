//! Several drawn things at once (ADR 0205): what they have in common, and
//! one change to all of them. Each change is one undo step, and when one of
//! them cannot take it none does, and the answer names that one.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{NodeRef, Principal, SesError, SesResult};
use ses_system::{ProtoRef, Resolved, Thing, ThingId, ValueOf, Worth};
use ses_system_store::Saved;
use ses_system_store::protos::{self, Changes};
use ses_units::Length;

use super::DraftService;
use crate::drawn;
use crate::dto::{DetailOfferDto, DrawnDto, EditSeveral, Several, SeveralChange, SeveralDto, SharedValueDto};

fn bad(m: impl Into<String>) -> SesError {
    SesError::Invalid(m.into())
}

/// "Wall 3: why", for an error about one of many.
fn naming(name: &str, e: SesError) -> SesError {
    match e {
        SesError::Invalid(why) if !why.starts_with(name) => bad(format!("{name}: {why}")),
        e => e,
    }
}

/// An amount to go up or down by, inches or a plain number, and whether it
/// was typed with a unit: `+6"`, `-1'`, `+2`. None for anything else.
fn by(text: &str) -> Option<Result<(f64, bool), String>> {
    let (sign, rest) = match text.trim().chars().next()? {
        '+' => (1.0, &text.trim()[1..]),
        '-' => (-1.0, &text.trim()[1..]),
        c @ '\u{2212}' => (-1.0, &text.trim()[c.len_utf8()..]),
        _ => return None,
    };
    if let Ok(n) = rest.trim().parse::<f64>() {
        return Some(Ok((sign * n, false)));
    }
    Some(match ses_units::parse(rest, ses_units::System::Imperial) {
        Ok(l) => Ok((sign * l.to_in_f64(), true)),
        Err(e) => Err(format!("\"{text}\" is not an amount to change by: {e}")),
    })
}

/// `v` changed by `(amount, unit)`, as it would be typed.
fn moved(v: &ValueOf, (amount, unit): (f64, bool)) -> Result<String, String> {
    let now = v.number().ok_or_else(|| format!("{} is \"{}\", not a number, so it cannot go up or down", v.name, v.text))?;
    let to = now + amount;
    if to <= 0.0 && now > 0.0 {
        return Err(format!("{} is {}, so it cannot go down by that much", v.name, v.text));
    }
    let plain = matches!(v.worth, Worth::Number(_)) && !unit;
    Ok(if plain { ((to * 1e6).round() / 1e6).to_string() } else { ses_units::exact(Length::from_in_f64(to)) })
}

impl DraftService {
    /// The things `ids` name: themselves, or all that is in an assembly.
    /// Pulled shapes are left out: they are changed in their drawing.
    fn several_of<'a>(&self, project: NodeRef, saved: &'a Saved, ids: &[String]) -> SesResult<Vec<&'a Thing>> {
        let assemblies = self.assembly_nodes(project)?;
        let (mut out, mut seen) = (Vec::new(), BTreeSet::new());
        for id in ids.iter().filter(|id| !id.starts_with("piece-")) {
            let node = id.parse::<NodeRef>().map_err(|_| SesError::NotFound(format!("{id} is not drawn in this project")))?;
            let all = if assemblies.contains(&node) { self.opened(project, [node].into())? } else { [node].into() };
            for n in all {
                match saved.model.get(&ThingId::new(n.to_string())) {
                    Some(t) if matches!(t.kind.as_str(), drawn::MODEL | drawn::LEVEL) => return Err(bad("Levels and the model itself are not changed here")),
                    Some(t) if seen.insert(n) => out.push(t),
                    Some(_) => {}
                    // A pulled shape in an assembly.
                    None if n != node => {}
                    None => return Err(SesError::NotFound(format!("{id} is not drawn in this project"))),
                }
            }
        }
        Ok(out)
    }

    /// `t`'s prototype as resolved from the project's library `all`; None for
    /// a plain shape.
    fn resolved(&self, all: &ses_system::Protos, cache: &mut BTreeMap<ProtoRef, Resolved>, t: &Thing) -> SesResult<Option<(NodeRef, ProtoRef)>> {
        let node: NodeRef = t.id.as_str().parse().map_err(|_| bad(format!("{} is not a saved thing", t.name)))?;
        let Some(made) = self.made_from(node)? else { return Ok(None) };
        if !cache.contains_key(&made.proto) {
            cache.insert(made.proto.clone(), all.resolve(&made.proto).map_err(bad)?);
        }
        Ok(Some((node, made.proto)))
    }

    /// What several things have in common, to change it for all of them.
    pub fn several(&self, p: &Principal, project: NodeRef, body: Several) -> SesResult<SeveralDto> {
        self.access(p, project)?;
        let saved = self.system().load(p, project)?;
        let things = self.several_of(project, &saved, &body.things)?;
        let (all, kinds) = (self.protos_of(project)?, self.kind_library());
        let mut cache = BTreeMap::new();
        let mut out = SeveralDto { revision: saved.revision, things: things.iter().map(|t| t.id.to_string()).collect(), ..SeveralDto::default() };
        // By name: in the first one's order, kept while every next one has it.
        let mut shared: Option<Vec<SharedValueDto>> = None;
        for t in &things {
            let Some((node, proto)) = self.resolved(&all, &mut cache, t)? else {
                out.plain += 1;
                continue;
            };
            let r = &cache[&proto];
            match out.made_from.iter_mut().find(|m| m.0 == proto.as_str()) {
                Some(m) => m.2 += 1,
                None => out.made_from.push((proto.as_str().to_string(), r.name.clone(), 1)),
            }
            let values = self.values_in(r, node, Some(t.body.sizes()))?;
            let have = shared.get_or_insert_with(|| values.iter().map(|v| SharedValueDto { name: v.name.clone(), texts: Vec::new(), here: 0, number: true }).collect());
            have.retain_mut(|s| {
                let Some(v) = values.iter().find(|v| v.name == s.name) else { return false };
                match s.texts.iter_mut().find(|x| x.0 == v.text) {
                    Some(x) => x.1 += 1,
                    None => s.texts.push((v.text.clone(), 1)),
                }
                s.here += usize::from(matches!(v.source, ses_system::Source::Here));
                s.number &= v.number().is_some();
                true
            });
        }
        out.values = shared.unwrap_or_default();
        out.values.iter_mut().for_each(|s| s.texts.sort_by_key(|x| std::cmp::Reverse(x.1)));
        out.made_from.sort_by_key(|m| std::cmp::Reverse(m.2));
        if out.plain == 0 && !cache.is_empty() {
            for id in all.protos.keys() {
                let Ok(o) = all.resolve(id) else { continue };
                if cache.values().all(|r| o.draw_by == r.draw_by && (kinds.is_a(&o.kind, &r.kind) || kinds.is_a(&r.kind, &o.kind))) {
                    out.alternatives.push(DetailOfferDto { proto: id.as_str().to_string(), name: o.name.clone() });
                }
            }
        }
        Ok(out)
    }

    /// Make one change to several things. One undo step.
    pub fn edit_several(&self, p: &Principal, project: NodeRef, body: EditSeveral) -> SesResult<DrawnDto> {
        self.edit_access(p, project)?;
        if matches!(body.change, SeveralChange::Verify(_)) && !p.can_run_analysis() {
            return Err(SesError::Forbidden("Only an engineer can verify what is drawn.".into()));
        }
        let mut notes = Vec::new();
        let mut out = self.journaled(p, project, || {
            self.all_or_none(p, project, || {
                let saved = self.system().load(p, project)?;
                if saved.revision != body.revision {
                    return Err(SesError::Conflict("The model changed since you opened it. Reload.".into()));
                }
                let things = self.several_of(project, &saved, &body.things)?;
                if things.is_empty() {
                    return Err(bad("Pick the things to change first"));
                }
                let revision = match &body.change {
                    SeveralChange::Values(set) => self.set_several(p, project, &saved, &things, set)?,
                    SeveralChange::Type(to) => {
                        let to = self.own(project, to)?;
                        let mut rev = saved.revision;
                        for t in &things {
                            rev = protos::change_proto(&self.system(), self.graph.as_ref(), p, project, rev, &t.id, &to).map_err(|e| naming(&t.name, e))?.0;
                            rev = protos::play_own_role(&self.system(), self.graph.as_ref(), p, project, rev, &t.id, &to)?.unwrap_or(rev);
                        }
                        rev
                    }
                    SeveralChange::Verify(on) => {
                        if let Some(t) = things.iter().find(|t| *on && !drawn::may_join_system(t.kind.as_str())) {
                            return Err(bad(format!("{} is not a member or an assembly, so it is not verified by itself. Leave it out.", t.name)));
                        }
                        let mut rev = saved.revision;
                        for t in &things {
                            let said = self.verify_now(p, project, &t.id, *on, rev)?;
                            notes.extend(said.into_iter().filter(|n| !notes.contains(n)).collect::<Vec<_>>());
                            rev = self.system().revision(project)?;
                        }
                        rev
                    }
                    SeveralChange::Right(right) => {
                        let mut rev = saved.revision;
                        for t in &things {
                            // A door went with its wall.
                            if !*right && self.system().load(p, project)?.model.get(&t.id).is_none() {
                                continue;
                            }
                            rev = self.check_proposed_now(p, project, t.id.as_str(), *right, rev)?.revision;
                        }
                        rev
                    }
                };
                let revision = match &body.change {
                    SeveralChange::Values(_) | SeveralChange::Type(_) => self.lift_what_rests(p, project, &saved, revision, &mut notes)?,
                    _ => revision,
                };
                self.note_openings(p, project, revision)
            })
        })?;
        out.notes.splice(0..0, notes);
        Ok(out)
    }

    /// What rests on what changed goes up or down with it.
    fn lift_what_rests(&self, p: &Principal, project: NodeRef, was: &Saved, revision: u64, notes: &mut Vec<String>) -> SesResult<u64> {
        let now = self.system().load(p, project)?;
        let Some(root) = Self::model_id(&now) else { return Ok(revision) };
        let mut sub = drawn::sub_model(&now.model, &root);
        let done = drawn::lift::lift(&drawn::sub_model(&was.model, &root), &mut sub, &self.kind_library());
        let names = |ids: &mut dyn Iterator<Item = &ThingId>| {
            let l: Vec<&str> = ids.filter_map(|id| now.model.get(id)).map(|t| t.name.as_str()).collect();
            if l.len() > 3 { format!("{} and {} more", l[..2].join(", "), l.len() - 2) } else { l.join(", ") }
        };
        for (id, stay) in &done.left {
            notes.push(format!("{} was left where it is: it also rests on {}, which did not move the same.", names(&mut [id].into_iter()), if stay.is_empty() { "things".to_string() } else { names(&mut stay.iter()) }));
        }
        if done.moved.is_empty() {
            return Ok(revision);
        }
        notes.insert(0, format!("{} went with what {} on.", names(&mut done.moved.iter().map(|m| &m.0)), if done.moved.len() == 1 { "it rests" } else { "they rest" }));
        let mut model = now.model.clone();
        for t in model.things.iter_mut().filter(|t| done.moved.iter().any(|m| m.0 == t.id)) {
            t.place = sub.get(&t.id).and_then(|s| s.place.clone());
        }
        Ok(self.system().save(p, project, revision, now.root.as_ref(), &model, &now.flows)?.revision)
    }

    fn set_several(&self, p: &Principal, project: NodeRef, saved: &Saved, things: &[&Thing], set: &[(String, Option<String>)]) -> SesResult<u64> {
        let all = self.protos_of(project)?;
        let mut cache = BTreeMap::new();
        let mut changes: Vec<Changes> = Vec::new();
        for t in things {
            let Some((node, proto)) = self.resolved(&all, &mut cache, t)? else {
                return Err(bad(format!("{} is a plain shape, with no values to change. Leave it out.", t.name)));
            };
            let values = self.values_in(&cache[&proto], node, Some(t.body.sizes()))?;
            let mut own = Vec::new();
            for (name, text) in set {
                let text = text.as_deref().map(str::trim).filter(|x| !x.is_empty());
                let to = match (text, text.and_then(by)) {
                    (_, Some(amount)) => {
                        let v = values.iter().find(|v| v.name == *name).ok_or_else(|| bad(format!("{} has no value {name}", t.name)))?;
                        Some(amount.and_then(|a| moved(v, a)).map_err(|why| bad(format!("{}: {why}", t.name)))?)
                    }
                    (Some(x), None) if name == "pitch" => Some(drawn::roof::pitch(x)),
                    (x, None) => x.map(String::from),
                };
                own.push((name.clone(), to));
            }
            self.give_connector_values(project, t.id.as_str(), &own)?;
            changes.push((t.id.clone(), own));
        }
        protos::set_many_and_fit(&self.system(), self.graph.as_ref(), p, project, saved.revision, &changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_amount_starts_with_its_sign() {
        assert_eq!(by("+6\""), Some(Ok((6.0, true))));
        assert_eq!(by("-1'"), Some(Ok((-12.0, true))));
        assert_eq!(by(" + 2 "), Some(Ok((2.0, false))));
        assert_eq!(by("\u{2212}0.5"), Some(Ok((-0.5, false))));
        assert_eq!(by("9'"), None);
        assert_eq!(by("8'-6\""), None, "a dash inside is only a foot mark's");
        assert!(by("+tall").unwrap().is_err());
    }
}
