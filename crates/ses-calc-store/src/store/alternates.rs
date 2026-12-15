//! Alternates: other choices a sheet offers beside its own (ADR 0079).
//!
//! A wood beam sheet picks one section. The office often gives the
//! contractor two or three that all work (an LVL, a glulam, built-up 2x).
//! Each such option is a relationship, not a list in the sheet's input:
//!
//! * an **option** node (space `calc_option`) holds the values of the
//!   method's [`Method::choice_fields`], content-addressed by method and
//!   values, so the same 3-1/2 x 11-7/8 LVL offered on ten sheets is one
//!   node, and "where is this section offered" is a walk of its edges;
//! * an **offer** node (space `calc_offer`), one per sheet,
//!   content-addressed by the sheet, with `offer.of` to the sheet and an
//!   `offer.is` edge (attr `rank`) to each option. Its record is only the
//!   options' labels in order, so its version moves exactly when the offer
//!   changes (the revision the screen saves against).
//!
//! An alternate is never stored with a result. It is checked again each
//! time it is read, with the sheet's own inputs, links and member reads,
//! so a change of loads that makes an alternate fail shows on the sheet
//! and the schedule at once.

use std::collections::BTreeMap;

use serde_json::Value;
use ses_calc::{Method, Outcome};
use ses_ports::cbor::Keyed;
use ses_ports::migrate::content_id;
use ses_ports::{
    Endpoint, ExpectVersion, GraphExt, NewEdge, NodeRef, Op, Principal, Record, SesError,
    SesResult, Tag, spaces,
};

use super::sheets::{name_of, natural};
use super::{CalcStore, Rec, calc_error, check_project_access, engineer, not_issued};
use crate::dto::*;
use crate::{keys, kinds};

/// An option node's record. Field numbers are forever.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct OptionRec {
    #[n(0)]
    method: String,
    /// One value per choice field, keyed by the field's name.
    #[n(1)]
    fields: Keyed<Value>,
}

impl Record for OptionRec {
    fn tags(&self) -> Vec<Tag> {
        Vec::new()
    }
}

/// An offer node's record: the options' labels, in order.
#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct OfferRec {
    #[n(0)]
    labels: Vec<String>,
}

impl Record for OfferRec {
    fn tags(&self) -> Vec<Tag> {
        Vec::new()
    }
}

/// The offer node of sheet `calc`.
pub(crate) fn offer_node(calc: NodeRef) -> NodeRef {
    NodeRef::new(spaces::CALC_OFFER.id, content_id(&format!("offer|{calc}")))
}

/// The option node of `fields` for `method`. `fields` is canonical (keys
/// sorted by `serde_json`'s map), so equal choices are one node.
fn option_node(method: &str, fields: &Value) -> NodeRef {
    NodeRef::new(spaces::CALC_OPTION.id, content_id(&format!("option|{method}|{fields}")))
}

/// Only the method's choice fields of `alt`, keyed by name.
fn choice_of(method: &dyn Method, alt: &Value) -> SesResult<Value> {
    let fields = method.choice_fields();
    if fields.is_empty() {
        return Err(SesError::Invalid(format!("{} offers no alternates.", method.name())));
    }
    let Some(obj) = alt.as_object() else {
        return Err(SesError::Invalid("An alternate is an object of choice fields.".into()));
    };
    let names: Vec<&str> = fields.iter().map(|f| f.trim_start_matches('/')).collect();
    if let Some(k) = obj.keys().find(|k| !names.contains(&k.as_str())) {
        return Err(SesError::Invalid(format!("'{k}' is not a choice of {}.", method.name())));
    }
    let mut out = serde_json::Map::new();
    for (path, name) in fields.iter().zip(&names) {
        if let Some(v) = alt.pointer(path) {
            out.insert(name.to_string(), v.clone());
        }
    }
    Ok(Value::Object(out))
}

/// `input` with the alternate's choice written over it.
fn with_choice(method: &dyn Method, input: &Value, choice: &Value) -> Value {
    let mut v = input.clone();
    for path in method.choice_fields() {
        if let Some(x) = choice.pointer(path) {
            ses_calc::schema::set(&mut v, path, x.clone());
        }
    }
    v
}

impl CalcStore {
    /// The options a sheet offers, ranked, each checked now.
    pub fn alternates(&self, p: &Principal, id: NodeRef) -> SesResult<AlternatesState> {
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        let choices = self.offered(id)?;
        let alternates = choices
            .into_iter()
            .map(|(option, choice)| self.check_alternate(method.as_ref(), project, id, &rec, option, choice))
            .collect::<SesResult<Vec<_>>>()?;
        Ok(AlternatesState { alternates, revision: self.graph.version(&offer_node(id))? })
    }

    /// Replace a sheet's offer with `body.alternates`, in that order. An
    /// alternate equal to the sheet's own choice, or to an earlier one, is
    /// dropped. Refused on an issued sheet.
    pub fn set_alternates(
        &self,
        p: &Principal,
        id: NodeRef,
        body: SetAlternates,
        expect: ExpectVersion,
    ) -> SesResult<AlternatesState> {
        engineer(p, "offer alternates")?;
        let (project, rec) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        not_issued(&rec)?;
        let method = self.registry.find(&rec.calculator).map_err(calc_error)?;
        let own = choice_of(method.as_ref(), &rec.input)?;
        let mut wanted: Vec<Value> = Vec::new();
        for alt in &body.alternates {
            let c = choice_of(method.as_ref(), alt)?;
            if c != own && !wanted.contains(&c) {
                wanted.push(c);
            }
        }
        if wanted.len() > MAX_ALTERNATES {
            return Err(SesError::Invalid(format!("A sheet offers at most {MAX_ALTERNATES} alternates.")));
        }
        let offer = offer_node(id);
        let mut ops: Vec<Op> = expect.op(offer).into_iter().collect();
        for e in self.graph.edges_at(&offer, Some(kinds::OFFER_IS))? {
            ops.push(Op::Unlink(e.id));
        }
        let mut labels = Vec::new();
        for (rank, c) in wanted.iter().enumerate() {
            let node = option_node(method.id(), c);
            if self.graph.get(&node)?.is_none() {
                ops.push(Op::put_record(node, &OptionRec { method: method.id().to_string(), fields: Keyed(c.clone()) })?);
            }
            let label = self.label_of(method.as_ref(), project, id, &rec, c)?;
            labels.push(label);
            ops.push(Op::Link(
                NewEdge::new(kinds::OFFER_IS, vec![Endpoint::new("offer", offer), Endpoint::new("option", node)])
                    .attr("rank", rank.to_string()),
            ));
        }
        if self.graph.edges_at(&offer, Some(kinds::OFFER_OF))?.is_empty() {
            ops.push(Op::Link(NewEdge::new(
                kinds::OFFER_OF,
                vec![Endpoint::new("offer", offer), Endpoint::new("calc", id)],
            )));
        }
        ops.push(Op::put_record(offer, &OfferRec { labels })?);
        self.graph.apply(ops)?;
        self.record(project, p, &format!("offered {} alternate(s) on {}", wanted.len(), rec.title));
        let state = self.alternates(p, id)?;
        self.changes.changed(&keys::alternates(id), state.revision);
        Ok(state)
    }

    /// The offer node and its edges, for deleting a sheet.
    pub(crate) fn offer_ops(&self, id: NodeRef, ops: &mut Vec<Op>) -> SesResult<()> {
        let offer = offer_node(id);
        if self.graph.get(&offer)?.is_none() {
            return Ok(());
        }
        for e in self.graph.edges_at(&offer, None)? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(Op::Delete { node: offer });
        Ok(())
    }

    /// Every sheet of every method that names a choice, with its members'
    /// marks, its own choice and its alternates: the project's schedules.
    pub fn schedule(&self, p: &Principal, project: NodeRef) -> SesResult<ScheduleDto> {
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let about = self.about_map(project)?;
        let mut groups: BTreeMap<String, ScheduleGroupDto> = BTreeMap::new();
        for node in self.list(p, project)? {
            let Some(method) = self.registry.get(&node.method) else { continue };
            if method.choice_fields().is_empty() {
                continue;
            }
            let (_, rec) = self.load(node.id)?;
            let mut marks: Vec<String> = self
                .graph
                .edges_at(&node.id, Some(kinds::CHECK_OF))?
                .iter()
                .filter(|e| e.role("check") == Some(node.id))
                .filter_map(|e| e.role("thing"))
                .map(|t| name_of(&about, t))
                .collect();
            marks.sort_by_key(|m| natural(m));
            marks.dedup();
            let outcome = Outcome::new(rec.result.clone());
            let alternates = self
                .offered(node.id)?
                .into_iter()
                .map(|(option, choice)| self.check_alternate(method.as_ref(), project, node.id, &rec, option, choice))
                .collect::<SesResult<Vec<_>>>()?;
            let group = groups.entry(method.id().to_string()).or_insert_with(|| ScheduleGroupDto {
                method: method.id().to_string(),
                name: method.name().to_string(),
                rows: Vec::new(),
            });
            group.rows.push(ScheduleRowDto {
                calc: node.id,
                title: node.title.clone(),
                marks,
                chosen: method.chosen_label(&rec.input, &outcome).unwrap_or_default(),
                ratio: worst(&node.governing),
                passes: node.passes,
                stale: node.stale,
                alternates,
            });
        }
        let mut groups: Vec<ScheduleGroupDto> = groups.into_values().collect();
        for g in &mut groups {
            g.rows.sort_by_key(|r| natural(r.marks.first().unwrap_or(&r.title)));
        }
        Ok(ScheduleDto { groups })
    }

    /// The sheet's options, ranked: (option node, choice values).
    fn offered(&self, id: NodeRef) -> SesResult<Vec<(NodeRef, Value)>> {
        let offer = offer_node(id);
        let mut out: Vec<(u32, NodeRef, Value)> = Vec::new();
        for e in self.graph.edges_at(&offer, Some(kinds::OFFER_IS))? {
            if e.role("offer") != Some(offer) {
                continue;
            }
            let Some(option) = e.role("option") else { continue };
            let Some(rec) = self.graph.get_cbor::<OptionRec>(&option)? else { continue };
            let rank = e.attr("rank").and_then(|r| r.parse().ok()).unwrap_or(u32::MAX);
            out.push((rank, option, rec.fields.0));
        }
        out.sort_by_key(|(rank, ..)| *rank);
        Ok(out.into_iter().map(|(_, n, v)| (n, v)).collect())
    }

    fn evaluate_choice(
        &self,
        method: &dyn Method,
        project: NodeRef,
        id: NodeRef,
        rec: &Rec,
        choice: &Value,
    ) -> SesResult<Result<(Value, Outcome), String>> {
        let input = with_choice(method, &rec.input, choice);
        let links = self.links_of(id)?;
        let reads = self.reads_of(id)?;
        Ok(match self.evaluate(method, project, &input, &links, &reads) {
            Ok(ev) => Ok((ev.input, ev.outcome)),
            Err(SesError::Invalid(e)) => Err(e),
            Err(e) => return Err(e),
        })
    }

    fn label_of(&self, method: &dyn Method, project: NodeRef, id: NodeRef, rec: &Rec, choice: &Value) -> SesResult<String> {
        Ok(match self.evaluate_choice(method, project, id, rec, choice)? {
            Ok((input, outcome)) => method.chosen_label(&input, &outcome).unwrap_or_else(|| choice.to_string()),
            Err(_) => choice.to_string(),
        })
    }

    fn check_alternate(
        &self,
        method: &dyn Method,
        project: NodeRef,
        id: NodeRef,
        rec: &Rec,
        option: NodeRef,
        choice: Value,
    ) -> SesResult<AlternateDto> {
        Ok(match self.evaluate_choice(method, project, id, rec, &choice)? {
            Ok((input, outcome)) => AlternateDto {
                option: Some(option),
                label: method.chosen_label(&input, &outcome).unwrap_or_default(),
                ratio: worst(&outcome.governing),
                passes: outcome.passes.unwrap_or(true),
                governing: outcome.governing,
                error: None,
                choice,
            },
            Err(e) => AlternateDto {
                option: Some(option),
                label: choice.to_string(),
                ratio: f64::NAN,
                passes: false,
                governing: Vec::new(),
                error: Some(e),
                choice,
            },
        })
    }
}

/// A sheet offers at most this many alternates.
pub const MAX_ALTERNATES: usize = 6;

fn worst(g: &[ses_calc::Governing]) -> f64 {
    g.iter().map(|x| x.ratio).filter(|r| r.is_finite()).fold(0.0, f64::max)
}
