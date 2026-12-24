//! One analysis sheet per group of alike members (ADR 0049).
//!
//! Applying a type makes a check slot on every thing that plays a role a
//! method checks. Most projects have many slots that differ only a little.
//! The grouper reads each slot's numbers (what its role's feeds read from
//! the thing), groups the slots with [`ses_system::group`] under the
//! project's rule, and keeps one sheet per group:
//!
//! * the sheet is a calc node with a `check.of` edge (attr `by` = `group`)
//!   to every member, so each member finds its sheet and the sheet lists
//!   its members;
//! * it has a `check.reads` edge per input per member, and evaluation feeds
//!   the input the worst number of them (the envelope), so a change to any
//!   member, and nothing else, marks the sheet stale;
//! * a slot filled by a check made by hand, or by an issued sheet, is left
//!   alone (pinned).
//!
//! The rule is a node of its own (space `sheet_rule`, one per project).

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use ses_ports::migrate::content_id;
use ses_ports::{
    Endpoint, ExpectVersion, GraphExt, NewEdge, NodeRef, Op, Principal, SesError, SesResult,
    Slot, ThingAbout, spaces,
};
use ses_system::{GroupRule, Member, Number, Tolerance, Worst};

use super::{BY_GROUP, BindingRec, CalcStore, check_project_access, engineer, of_edge, read_edge};
use crate::dto::*;
use crate::kinds;

/// Properties that never split a group, beside the core's own (a mark, a
/// name): a bearing length already moves the span.
const IGNORE: &[&str] = &["bearing"];

/// Plans applied at most, one after another, when loads arriving from the
/// sheets one plan made regroup the members they feed.
const PASSES: u32 = 6;

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct InputTolRec {
    #[n(0)]
    input: String,
    #[n(1)]
    percent: f64,
    #[n(2)]
    absolute: f64,
}

#[derive(Debug, Clone, PartialEq, minicbor::Encode, minicbor::Decode)]
struct RuleRec {
    #[n(0)]
    percent: f64,
    #[n(1)]
    absolute: f64,
    #[n(2)]
    inputs: Vec<InputTolRec>,
    #[n(3)]
    ignore: Vec<String>,
    #[n(4)]
    most: u32,
}

/// The rule node of `project`.
pub fn rule_node(project: NodeRef) -> NodeRef {
    NodeRef::new(
        spaces::SHEET_RULE.id,
        content_id(&format!("sheet-rule|{project}")),
    )
}

/// The rule a project starts with.
pub fn default_rule() -> GroupRule {
    let mut rule = GroupRule::default();
    rule.ignore.extend(IGNORE.iter().map(|s| s.to_string()));
    rule
}

fn rule_to_dto(rule: &GroupRule) -> SheetRuleDto {
    SheetRuleDto {
        percent: rule.tolerance.percent,
        absolute: rule.tolerance.absolute,
        inputs: rule
            .inputs
            .iter()
            .map(|(k, t)| InputToleranceDto {
                input: k.clone(),
                percent: t.percent,
                absolute: t.absolute,
            })
            .collect(),
        ignore: rule.ignore.iter().cloned().collect(),
        most: rule.most,
    }
}

fn rule_from_dto(dto: &SheetRuleDto) -> SesResult<GroupRule> {
    let ok = |p: f64, a: f64| p.is_finite() && a.is_finite() && (0.0..=100.0).contains(&p) && a >= 0.0;
    if !ok(dto.percent, dto.absolute) || dto.inputs.iter().any(|i| !ok(i.percent, i.absolute)) {
        return Err(SesError::Invalid(
            "A tolerance is 0 to 100 percent, and an allowance is not negative.".into(),
        ));
    }
    Ok(GroupRule {
        tolerance: Tolerance::new(dto.percent, dto.absolute),
        inputs: dto
            .inputs
            .iter()
            .filter(|i| !i.input.trim().is_empty())
            .map(|i| (i.input.trim().to_string(), Tolerance::new(i.percent, i.absolute)))
            .collect(),
        ignore: dto
            .ignore
            .iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        most: dto.most,
    })
}

/// The unit an input pointer is in, from its name (`/span_ft` is in feet).
fn unit_of(input: &str, source: &str) -> &'static str {
    let name = input.rsplit('/').next().unwrap_or(input);
    let suffix = name.rsplit('_').next().unwrap_or("");
    match suffix {
        "ft" => "ft",
        "in" => "in",
        "lb" => "lb",
        "k" | "kip" | "kips" => "kip",
        "plf" => "plf",
        "psf" => "psf",
        _ if source.starts_with(super::FLOW_READING) => "",
        _ => "in",
    }
}

/// A role name as people read it (`$header` reads "header").
fn role_word(role: &str) -> String {
    role.trim_start_matches('$').replace('_', " ")
}

pub(super) fn name_of(about: &BTreeMap<NodeRef, ThingAbout>, thing: NodeRef) -> String {
    match about.get(&thing) {
        Some(a) if !a.name.trim().is_empty() => a.name.clone(),
        Some(a) => match a.props.get("mark") {
            Some(m) if !m.trim().is_empty() => m.clone(),
            _ => format!("{} {}", a.kind.rsplit('/').next().unwrap_or(&a.kind), short(thing)),
        },
        None => short(thing),
    }
}

fn short(n: NodeRef) -> String {
    let s = n.to_string();
    let tail: String = s.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    format!("#{tail}")
}

/// A name that sorts H2 before H10.
pub(super) fn natural(name: &str) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut digits = String::new();
    for c in name.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            if !digits.is_empty() {
                out.push((std::mem::take(&mut text), digits.parse().unwrap_or(0)));
                digits.clear();
            }
            text.push(c);
        }
    }
    out.push((text, digits.parse().unwrap_or(0)));
    out
}

/// A sheet's title from its members: "header: H1, H2, H3 (+4)".
fn auto_title(role: &str, names: &[String]) -> String {
    let shown: Vec<&str> = names.iter().take(4).map(String::as_str).collect();
    let mut t = format!("{}: {}", role_word(role), shown.join(", "));
    if names.len() > shown.len() {
        t.push_str(&format!(" (+{})", names.len() - shown.len()));
    }
    t.chars().take(120).collect()
}

/// One slot with the numbers its feeds read.
struct Read {
    slot: Slot,
    numbers: Vec<MemberNumberDto>,
}

/// A sheet that fills slots, as found on the graph.
#[derive(Clone)]
struct Existing {
    id: NodeRef,
    method: String,
    grouped: bool,
    issued: bool,
    /// (thing, role) it covers.
    covers: BTreeSet<(NodeRef, String)>,
    reads: BTreeSet<(String, NodeRef, String, String, bool)>,
    title: String,
}

/// The planned groups, with what each will reuse.
struct Plan {
    dto: SheetPlanDto,
    /// Per planned sheet: (of, reads), in `dto.sheets` order.
    edges: Vec<(Vec<CheckOf>, Vec<ThingInput>)>,
    /// Per planned sheet: an existing sheet whose inputs a new sheet starts
    /// from (one that covered its governing member before).
    seeds: Vec<Option<NodeRef>>,
    /// Old titles that were automatic, per changed sheet.
    auto_titled: BTreeSet<NodeRef>,
}

impl CalcStore {
    /// The project's rule and its node's version.
    pub fn sheet_rule(&self, p: &Principal, project: NodeRef) -> SesResult<(SheetRuleDto, u64)> {
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let (rule, v) = self.rule(project)?;
        Ok((rule_to_dto(&rule), v))
    }

    fn rule(&self, project: NodeRef) -> SesResult<(GroupRule, u64)> {
        let node = rule_node(project);
        let Some(rec) = self.graph.get_cbor::<RuleRec>(&node)? else {
            return Ok((default_rule(), 0));
        };
        let rule = GroupRule {
            tolerance: Tolerance::new(rec.percent, rec.absolute),
            inputs: rec
                .inputs
                .into_iter()
                .map(|i| (i.input, Tolerance::new(i.percent, i.absolute)))
                .collect(),
            ignore: rec.ignore.into_iter().collect(),
            most: rec.most,
        };
        Ok((rule, self.graph.version(&node)?))
    }

    /// Save the project's rule. Refused (409) unless the rule is still at
    /// `expect`. Answers the rule as saved and its version.
    pub fn save_sheet_rule(
        &self,
        p: &Principal,
        project: NodeRef,
        dto: SheetRuleDto,
        expect: ExpectVersion,
    ) -> SesResult<(SheetRuleDto, u64)> {
        engineer(p, "change how sheets are shared")?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        let rule = rule_from_dto(&dto)?;
        let node = rule_node(project);
        let rec = RuleRec {
            percent: rule.tolerance.percent,
            absolute: rule.tolerance.absolute,
            inputs: rule
                .inputs
                .iter()
                .map(|(k, t)| InputTolRec {
                    input: k.clone(),
                    percent: t.percent,
                    absolute: t.absolute,
                })
                .collect(),
            ignore: rule.ignore.iter().cloned().collect(),
            most: rule.most,
        };
        let mut ops: Vec<Op> = expect.op(node).into_iter().collect();
        let first = self.graph.get_cbor::<RuleRec>(&node)?.is_none();
        ops.push(Op::put_cbor(node, &rec)?);
        if first {
            ops.push(Op::Link(NewEdge::new(
                kinds::RULE_OF,
                vec![Endpoint::new("rule", node), Endpoint::new("project", project)],
            )));
        }
        self.graph.apply(ops)?;
        let v = self.graph.version(&node)?;
        Ok((rule_to_dto(&rule), v))
    }

    /// What applying the grouper would do now.
    pub fn sheet_plan(&self, p: &Principal, project: NodeRef) -> SesResult<SheetPlanDto> {
        check_project_access(self.graph.as_ref(), p, project, false)?;
        Ok(self.plan(project)?.dto)
    }

    /// Make, move and retire sheets so each group of alike members has one.
    /// Plans again after each pass while loads from new sheets regroup the
    /// members they feed.
    pub fn make_sheets(&self, p: &Principal, project: NodeRef) -> SesResult<SheetRunDto> {
        engineer(p, "run analyses")?;
        check_project_access(self.graph.as_ref(), p, project, true)?;
        let mut run = SheetRunDto::default();
        let mut seen: BTreeSet<Vec<(Vec<NodeRef>, String)>> = BTreeSet::new();
        for _ in 0..PASSES {
            let plan = self.plan(project)?;
            if plan.dto.settled() {
                break;
            }
            // A plan already applied once that comes back means two plans
            // take turns: stop rather than go round.
            let shape: Vec<(Vec<NodeRef>, String)> = plan
                .dto
                .sheets
                .iter()
                .map(|s| (s.members.iter().map(|m| m.thing).collect(), s.method.clone()))
                .collect();
            if !seen.insert(shape) {
                break;
            }
            run.passes += 1;
            self.apply_plan(p, project, plan, &mut run)?;
        }
        // What a later pass kept was made or changed by an earlier one.
        run.kept.retain(|k| !run.created.contains(k) && !run.changed.contains(k));
        run.kept.sort();
        run.kept.dedup();
        run.changed.retain(|c| !run.created.contains(c));
        run.changed.sort();
        run.changed.dedup();
        run.created.retain(|c| !run.retired.contains(c));
        run.changed.retain(|c| !run.retired.contains(c));
        run.kept.retain(|c| !run.retired.contains(c));
        let made = run.created.len() + run.changed.len();
        if made > 0 || !run.retired.is_empty() {
            self.record(
                project,
                p,
                &format!(
                    "grouped members: {} new, {} moved, {} retired sheets",
                    run.created.len(),
                    run.changed.len(),
                    run.retired.len()
                ),
            );
        }
        Ok(run)
    }

    /// The members a sheet covers, with their numbers and the envelope.
    pub fn covers(&self, p: &Principal, id: NodeRef) -> SesResult<CoversDto> {
        let (project, _) = self.load(id)?;
        check_project_access(self.graph.as_ref(), p, project, false)?;
        let about = self.about_map(project)?;
        let mut grouped = false;
        let mut roles: BTreeMap<NodeRef, String> = BTreeMap::new();
        for e in self.graph.edges_at(&id, Some(kinds::CHECK_OF))? {
            if e.role("check") != Some(id) {
                continue;
            }
            if let Some(t) = e.role("thing") {
                grouped |= e.attr("by") == Some(BY_GROUP);
                roles.insert(t, e.attr("role").unwrap_or("").to_string());
            }
        }
        let reads = self.reads_of(id)?;
        let mut numbers: BTreeMap<NodeRef, Vec<MemberNumberDto>> = BTreeMap::new();
        for r in &reads {
            let (n, lost) = match self.number(r) {
                Ok(x) => x,
                Err(_) => continue,
            };
            let entry = numbers.entry(r.thing).or_default();
            for (input, value) in n {
                entry.push(MemberNumberDto {
                    unit: unit_of(&r.field, &r.reading).to_string(),
                    input,
                    value,
                    low: r.low,
                    lost,
                });
            }
        }
        // Worst first by the first input, then by name.
        let mut things: Vec<NodeRef> = roles.keys().copied().collect();
        let first = |t: &NodeRef| numbers.get(t).and_then(|n| n.first()).map(|n| if n.low { n.value } else { -n.value });
        things.sort_by(|a, b| {
            first(a)
                .partial_cmp(&first(b))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| natural(&name_of(&about, *a)).cmp(&natural(&name_of(&about, *b))))
        });
        let (members, envelope) = covered(&things, &roles, &numbers, &about);
        Ok(CoversDto {
            check: id,
            grouped,
            members,
            envelope,
        })
    }

    pub(super) fn about_map(&self, project: NodeRef) -> SesResult<BTreeMap<NodeRef, ThingAbout>> {
        let Some(reader) = &self.things else {
            return Ok(BTreeMap::new());
        };
        Ok(reader
            .about(project)?
            .into_iter()
            .map(|a| (a.thing, a))
            .collect())
    }

    /// The numbers one read gives, named by input: one for a number, three
    /// (largest axial, shear, moment over the cases) for case loads.
    /// `true` when something upstream is not checked yet.
    fn number(&self, r: &ThingInput) -> SesResult<(Vec<(String, f64)>, bool)> {
        let mut bindings: BTreeMap<String, BindingRec> = BTreeMap::new();
        let v = self.read_thing_input(r, &mut bindings)?;
        let lost = bindings.values().any(|b| b.lost);
        Ok(match v {
            Value::Number(x) => (vec![(r.field.clone(), x.as_f64().unwrap_or(0.0))], lost),
            Value::Null => (vec![(r.field.clone(), 0.0)], lost),
            other => {
                let loads: ses_check::CaseLoads = serde_json::from_value(other)
                    .map_err(|e| SesError::Invalid(format!("{}: {e}", r.field)))?;
                let big = |f: fn(&ses_check::CaseLoad) -> f64| {
                    loads.loads.iter().map(|l| f(l).abs()).fold(0.0, f64::max)
                };
                (
                    vec![
                        (format!("{} axial", r.field), big(|l| l.axial)),
                        (format!("{} shear", r.field), big(|l| l.shear)),
                        (format!("{} moment", r.field), big(|l| l.moment)),
                    ],
                    lost,
                )
            }
        })
    }

    /// Every sheet that fills a slot of `project`.
    fn existing(&self, slots: &[Slot]) -> SesResult<BTreeMap<NodeRef, Existing>> {
        let mut out: BTreeMap<NodeRef, Existing> = BTreeMap::new();
        let things: BTreeSet<NodeRef> = slots.iter().map(|s| s.thing).collect();
        for thing in &things {
            for e in self.graph.edges_at(thing, Some(kinds::CHECK_OF))? {
                let Some(id) = e.role("check").filter(|_| e.role("thing") == Some(*thing)) else {
                    continue;
                };
                if out.contains_key(&id) {
                    continue;
                }
                let Ok((_, rec)) = self.load(id) else { continue };
                let mut ex = Existing {
                    id,
                    method: rec.calculator.clone(),
                    grouped: false,
                    issued: rec.issued_at.is_some(),
                    covers: BTreeSet::new(),
                    reads: BTreeSet::new(),
                    title: rec.title.clone(),
                };
                for o in self.graph.edges_at(&id, Some(kinds::CHECK_OF))? {
                    if o.role("check") != Some(id) {
                        continue;
                    }
                    if let Some(t) = o.role("thing") {
                        ex.grouped |= o.attr("by") == Some(BY_GROUP);
                        ex.covers.insert((t, o.attr("role").unwrap_or("").to_string()));
                    }
                }
                for r in self.reads_of(id)? {
                    ex.reads.insert((r.field, r.thing, r.reading, r.unit, r.low));
                }
                out.insert(id, ex);
            }
        }
        Ok(out)
    }

    fn plan(&self, project: NodeRef) -> SesResult<Plan> {
        let (rule, rule_revision) = self.rule(project)?;
        let reader = self.things.as_ref().ok_or_else(|| {
            SesError::Invalid("This server cannot read things for checks.".into())
        })?;
        let slots = reader.slots(project)?;
        let about = self.about_map(project)?;
        let existing = self.existing(&slots)?;

        // Who fills each slot now.
        let mut pinned = Vec::new();
        let mut current: BTreeMap<(NodeRef, String), NodeRef> = BTreeMap::new();
        let mut free: Vec<&Slot> = Vec::new();
        for s in &slots {
            let key = (s.thing, s.role.clone());
            let fills: Vec<&Existing> = existing
                .values()
                .filter(|e| e.method == s.method && e.covers.contains(&key))
                .collect();
            if let Some(hand) = fills.iter().find(|e| !e.grouped || e.issued) {
                pinned.push(PinnedDto {
                    thing: s.thing,
                    name: name_of(&about, s.thing),
                    role: s.role.clone(),
                    method: s.method.clone(),
                    check: hand.id,
                    why: if hand.issued {
                        "its sheet is issued".into()
                    } else {
                        "its sheet was made by hand".into()
                    },
                });
                continue;
            }
            if let Some(g) = fills.first() {
                current.insert(key, g.id);
            }
            free.push(s);
        }

        // Read each free slot's numbers.
        let mut unread = Vec::new();
        let mut read: Vec<Read> = Vec::new();
        for s in free {
            let mut numbers = Vec::new();
            let mut why = None;
            for f in &s.feeds {
                let r = ThingInput {
                    field: f.input.clone(),
                    thing: s.thing,
                    reading: f.source.clone(),
                    unit: unit_of(&f.input, &f.source).to_string(),
                    low: f.low,
                };
                match self.number(&r) {
                    Ok((list, lost)) => {
                        for (input, value) in list {
                            numbers.push(MemberNumberDto {
                                input,
                                value,
                                unit: r.unit.clone(),
                                low: f.low,
                                lost,
                            });
                        }
                    }
                    Err(e) => {
                        why = Some(e.to_string());
                        break;
                    }
                }
            }
            match why {
                Some(why) => unread.push(UnreadDto {
                    thing: s.thing,
                    name: name_of(&about, s.thing),
                    role: s.role.clone(),
                    method: s.method.clone(),
                    why,
                }),
                None => read.push(Read { slot: s.clone(), numbers }),
            }
        }

        // Group. Members that tie come out by name, then by node.
        read.sort_by_cached_key(|r| (natural(&name_of(&about, r.slot.thing)), r.slot.thing));
        let members: Vec<Member> = read
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let kind = about.get(&r.slot.thing).map(|a| a.kind.as_str()).unwrap_or("");
                let empty = BTreeMap::new();
                let props = about.get(&r.slot.thing).map(|a| &a.props).unwrap_or(&empty);
                Member {
                    id: format!("{i:08}"),
                    bucket: rule.bucket(&[&r.slot.method, &r.slot.role, kind], props),
                    numbers: r
                        .numbers
                        .iter()
                        .map(|n| Number {
                            input: n.input.clone(),
                            value: n.value,
                            worst: if n.low { Worst::Low } else { Worst::High },
                        })
                        .collect(),
                }
            })
            .collect();
        let groups = ses_system::group(&rule, &members);

        // Match groups to the grouper's sheets: each sheet goes to the
        // group that shares most members with it, once.
        let mut used: BTreeSet<NodeRef> = BTreeSet::new();
        let mut sheets = Vec::new();
        let mut edges = Vec::new();
        let mut seeds = Vec::new();
        let mut auto_titled = BTreeSet::new();
        for g in &groups {
            let rs: Vec<&Read> = g.members.iter().map(|i| &read[i.parse::<usize>().unwrap_or(0)]).collect();
            let slot0 = &rs[0].slot;
            let want: BTreeSet<(NodeRef, String)> =
                rs.iter().map(|r| (r.slot.thing, r.slot.role.clone())).collect();
            let mut votes: BTreeMap<NodeRef, usize> = BTreeMap::new();
            for k in &want {
                if let Some(c) = current.get(k)
                    && !used.contains(c)
                {
                    *votes.entry(*c).or_default() += 1;
                }
            }
            let pick = votes
                .iter()
                .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                .map(|(c, _)| *c);
            let of: Vec<CheckOf> = rs
                .iter()
                .map(|r| CheckOf {
                    thing: r.slot.thing,
                    role: r.slot.role.clone(),
                })
                .collect();
            let mut reads = Vec::new();
            for f in &slot0.feeds {
                for r in &rs {
                    reads.push(ThingInput {
                        field: f.input.clone(),
                        thing: r.slot.thing,
                        reading: f.source.clone(),
                        unit: unit_of(&f.input, &f.source).to_string(),
                        low: f.low,
                    });
                }
            }
            let names: Vec<String> = rs.iter().map(|r| name_of(&about, r.slot.thing)).collect();
            let title = auto_title(&slot0.role, &names);
            let change = match pick {
                None => SheetChange::New,
                Some(c) => {
                    used.insert(c);
                    let ex = &existing[&c];
                    let reads_now: BTreeSet<_> = reads
                        .iter()
                        .map(|r| (r.field.clone(), r.thing, r.reading.clone(), r.unit.clone(), r.low))
                        .collect();
                    // The sheet's title is the grouper's while it still reads
                    // "<role>: ..."; one the engineer renamed is kept.
                    if ex.title.starts_with(&format!("{}: ", role_word(&slot0.role))) {
                        auto_titled.insert(c);
                    }
                    if ex.covers == want && ex.reads == reads_now {
                        SheetChange::Keep
                    } else {
                        SheetChange::Change
                    }
                }
            };
            // A new sheet starts from the inputs of the sheet its governing
            // member had, when that sheet goes away or moves on.
            let seed = if pick.is_none() {
                current.get(&(slot0.thing, slot0.role.clone())).copied()
            } else {
                None
            };
            let roles: BTreeMap<NodeRef, String> =
                rs.iter().map(|r| (r.slot.thing, r.slot.role.clone())).collect();
            let numbers: BTreeMap<NodeRef, Vec<MemberNumberDto>> =
                rs.iter().map(|r| (r.slot.thing, r.numbers.clone())).collect();
            let things: Vec<NodeRef> = rs.iter().map(|r| r.slot.thing).collect();
            let (members, envelope) = covered(&things, &roles, &numbers, &about);
            sheets.push(PlannedSheetDto {
                method: slot0.method.clone(),
                method_name: self
                    .registry
                    .get(&slot0.method)
                    .map(|m| m.name().to_string())
                    .unwrap_or_else(|| slot0.method.clone()),
                role: slot0.role.clone(),
                title,
                change,
                check: pick,
                members,
                envelope,
            });
            edges.push((of, reads));
            seeds.push(seed);
        }
        let retire: Vec<NodeRef> = existing
            .values()
            .filter(|e| e.grouped && !e.issued && !used.contains(&e.id))
            .map(|e| e.id)
            .collect();
        Ok(Plan {
            dto: SheetPlanDto {
                rule: rule_to_dto(&rule),
                rule_revision,
                sheets,
                retire,
                pinned,
                unread,
            },
            edges,
            seeds,
            auto_titled,
        })
    }

    fn apply_plan(
        &self,
        p: &Principal,
        project: NodeRef,
        plan: Plan,
        run: &mut SheetRunDto,
    ) -> SesResult<()> {
        // A new sheet may start from a retired one's inputs: read them first.
        let seeds: Vec<Option<(Value, Vec<LinkChoice>)>> = plan
            .seeds
            .iter()
            .map(|s| s.and_then(|id| self.seed_of(id).ok()))
            .collect();
        // Retire next, so a member is never on two of the grouper's sheets
        // at once (a flow would add both sheets' loads).
        for id in &plan.dto.retire {
            match self.delete(p, *id) {
                Ok(()) => run.retired.push(*id),
                Err(e) => run.failed.push((id.to_string(), e.to_string())),
            }
        }
        // Moved sheets give up members before new sheets take them.
        let mut order: Vec<usize> = (0..plan.dto.sheets.len()).collect();
        order.sort_by_key(|i| match plan.dto.sheets[*i].change {
            SheetChange::Keep => 0,
            SheetChange::Change => 1,
            SheetChange::New => 2,
        });
        // Unlink every moved sheet's members first, then link the new ones.
        for i in &order {
            let s = &plan.dto.sheets[*i];
            if s.change != SheetChange::Change {
                continue;
            }
            let id = s.check.expect("a changed sheet has a check");
            let mut ops = Vec::new();
            for e in self.graph.edges_at(&id, Some(kinds::CHECK_OF))? {
                if e.role("check") == Some(id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
            for e in self.graph.edges_at(&id, Some(kinds::READS))? {
                if e.role("check") == Some(id) {
                    ops.push(Op::Unlink(e.id));
                }
            }
            self.graph.apply(ops)?;
        }
        for i in order {
            let s = &plan.dto.sheets[i];
            let (of, reads) = &plan.edges[i];
            match s.change {
                SheetChange::Keep => {
                    if let Some(id) = s.check {
                        run.kept.push(id);
                    }
                }
                SheetChange::Change => {
                    let id = s.check.expect("a changed sheet has a check");
                    let mut ops = Vec::new();
                    for o in of {
                        ops.push(Op::Link(of_edge(id, o, true)));
                    }
                    for r in reads {
                        ops.push(Op::Link(read_edge(id, r)));
                    }
                    self.graph.apply(ops)?;
                    let (_, rec) = self.load(id)?;
                    let title = if plan.auto_titled.contains(&id) {
                        s.title.clone()
                    } else {
                        rec.title.clone()
                    };
                    match self.save(
                        p,
                        id,
                        SaveNode {
                            exprs: rec.exprs.clone(),
                            title,
                            input: rec.input.clone(),
                        },
                        ExpectVersion::default(),
                    ) {
                        Ok(_) => run.changed.push(id),
                        Err(e) => run.failed.push((s.title.clone(), e.to_string())),
                    }
                }
                SheetChange::New => {
                    let (input, links) = match &seeds[i] {
                        Some((input, links)) => (Some(input.clone()), Some(links.clone())),
                        None => (None, None),
                    };
                    let node = NewNode {
                        method: s.method.clone(),
                        title: s.title.clone(),
                        input,
                        links,
                        ..NewNode::default()
                    };
                    match self.create_with(p, project, node, of, reads, true) {
                        Ok(dto) => run.created.push(dto.id),
                        Err(e) => run.failed.push((s.title.clone(), e.to_string())),
                    }
                }
            }
        }
        Ok(())
    }

    /// A sheet's inputs and links, for a new sheet to start from. Read
    /// before the sheet is deleted or moved.
    fn seed_of(&self, id: NodeRef) -> SesResult<(Value, Vec<LinkChoice>)> {
        let (_, rec) = self.load(id)?;
        let links = self
            .links_of(id)?
            .into_iter()
            .map(|(field, value)| LinkChoice {
                field,
                value: Some(value),
            })
            .collect();
        Ok((rec.input, links))
    }
}

/// Members (governing first) and the envelope, from each member's numbers.
fn covered(
    things: &[NodeRef],
    roles: &BTreeMap<NodeRef, String>,
    numbers: &BTreeMap<NodeRef, Vec<MemberNumberDto>>,
    about: &BTreeMap<NodeRef, ThingAbout>,
) -> (Vec<CoveredDto>, Vec<EnvelopeDto>) {
    let mut envelope: Vec<EnvelopeDto> = Vec::new();
    for t in things {
        for n in numbers.get(t).into_iter().flatten() {
            let worst = if n.low { Worst::Low } else { Worst::High };
            match envelope.iter_mut().find(|e| e.input == n.input) {
                Some(e) => {
                    if worst.worse(n.value, e.value) {
                        e.value = n.value;
                        e.governing = *t;
                        e.governing_name = name_of(about, *t);
                    }
                    e.lost |= n.lost;
                }
                None => envelope.push(EnvelopeDto {
                    input: n.input.clone(),
                    value: n.value,
                    unit: n.unit.clone(),
                    low: n.low,
                    governing: *t,
                    governing_name: name_of(about, *t),
                    lost: n.lost,
                }),
            }
        }
    }
    let members = things
        .iter()
        .map(|t| CoveredDto {
            thing: *t,
            name: name_of(about, *t),
            kind: about.get(t).map(|a| a.kind.clone()).unwrap_or_default(),
            role: roles.get(t).cloned().unwrap_or_default(),
            numbers: numbers.get(t).cloned().unwrap_or_default(),
            governs: envelope
                .iter()
                .filter(|e| e.governing == *t)
                .map(|e| e.input.clone())
                .collect(),
        })
        .collect();
    (members, envelope)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_come_from_the_input_name() {
        assert_eq!(unit_of("/span_ft", "span"), "ft");
        assert_eq!(unit_of("/wind_lb", "flow.lateral/wind_lb"), "lb");
        assert_eq!(unit_of("/loads", "flow.force"), "");
        assert_eq!(unit_of("/depth", "size.z"), "in");
    }

    #[test]
    fn the_worst_of_two_reads_is_taken_input_by_input() {
        use serde_json::json;
        let w = super::super::worst_of;
        assert_eq!(w(json!(3.0), json!(5.0), false).unwrap(), json!(5.0));
        assert_eq!(w(json!(3.0), json!(5.0), true).unwrap(), json!(3.0));
        let a = json!({"loads": [{"case": "dead", "axial": 100.0, "shear": -40.0, "moment": 0.0}]});
        let b = json!({"loads": [
            {"case": "dead", "axial": 80.0, "shear": -60.0, "moment": 5.0},
            {"case": "snow", "axial": 50.0, "shear": 0.0, "moment": 0.0}
        ]});
        let got: ses_check::CaseLoads = serde_json::from_value(w(a, b, false).unwrap()).unwrap();
        let d = got.loads.iter().find(|l| l.case == ses_check::LoadCase::Dead).unwrap();
        assert_eq!((d.axial, d.shear, d.moment), (100.0, -60.0, 5.0));
        assert_eq!(got.loads.len(), 2);
    }

    #[test]
    fn names_sort_by_their_numbers() {
        let mut v = vec!["H10", "H2", "H1"];
        v.sort_by_key(|n| natural(n));
        assert_eq!(v, vec!["H1", "H2", "H10"]);
    }

    #[test]
    fn a_title_names_a_few_members_and_counts_the_rest() {
        let names: Vec<String> = (1..=6).map(|i| format!("H{i}")).collect();
        assert_eq!(auto_title("$header", &names), "header: H1, H2, H3, H4 (+2)");
    }
}
