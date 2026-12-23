use std::collections::HashMap;

use rust_decimal::Decimal;
use ses_ports::focus::RateAsk;
use ses_ports::{NodeRef, Op, Principal, SesError, SesResult, current_work_name, now_ms, spaces};

use super::money::{from_cents, to_cents};
use super::service::{ClassRec, InvoiceService, RateRec, ScheduleRec};
use super::store::{Persist, link, refs};
use crate::dto::*;
use crate::kinds;

impl InvoiceService {
    pub(super) fn latest_rate(&self, project: NodeRef) -> SesResult<Option<(NodeRef, RateRec)>> {
        let mut best: Option<(NodeRef, RateRec)> = None;
        for edge in self.graph.edges_at(&project, Some(kinds::RATE))? {
            let Some(node) = edge.role("rate") else {
                continue;
            };
            if let Some(rec) = RateRec::read(&*self.graph, node)?
                && rec.class.is_empty()
            {
                if best
                    .as_ref()
                    .map(|(n, b)| (rec.created_at, node) > (b.created_at, *n))
                    .unwrap_or(true)
                {
                    best = Some((node, rec));
                }
            }
        }
        Ok(best)
    }

    pub(super) fn rate_dto(rec: &RateRec) -> RateDto {
        RateDto {
            project: rec.project,
            hourly_rate: from_cents(rec.cents),
            set_at: rec.created_at,
            set_by: rec.set_by,
        }
    }

    pub fn get_rate(&self, p: &Principal, project: NodeRef) -> SesResult<Option<RateDto>> {
        Self::require_view(p)?;
        Ok(self.latest_rate(project)?.map(|(_, r)| Self::rate_dto(&r)))
    }

    /// The current rate for every project that has one.
    pub fn list_rates(&self, p: &Principal) -> SesResult<Vec<RateDto>> {
        Self::require_view(p)?;
        let mut latest: HashMap<NodeRef, (NodeRef, RateRec)> = HashMap::new();
        for (node, rec) in RateRec::list(&*self.graph)? {
            if !rec.class.is_empty() {
                continue;
            }
            let newer = latest
                .get(&rec.project)
                .map(|(n, cur)| (rec.created_at, node) > (cur.created_at, *n))
                .unwrap_or(true);
            if newer {
                latest.insert(rec.project, (node, rec));
            }
        }
        let mut out: Vec<RateDto> = latest.values().map(|(_, r)| Self::rate_dto(r)).collect();
        out.sort_by_key(|r| r.project);
        Ok(out)
    }

    pub fn set_rate(&self, p: &Principal, project: NodeRef, body: SetRate) -> SesResult<RateDto> {
        Self::require_manage(p)?;
        let class = clean_class(&body.class)?;
        let cents = to_cents(body.hourly_rate, "The rate")?;
        if cents <= 0 {
            return Err(SesError::Invalid("The rate must be more than zero.".into()));
        }
        if cents > 1_000_000 {
            return Err(SesError::Invalid(
                "That hourly rate is too high to be right.".into(),
            ));
        }
        self.projects.project_info(project)?;
        let node = self.graph.alloc_node(spaces::RATE)?;
        let rec = RateRec {
            project,
            cents,
            set_by: p.person,
            created_at: now_ms(),
            class,
        };
        self.graph.apply(vec![
            rec.body_op(node)?,
            link(kinds::RATE, "rate", node, "project", project),
            link(refs::SET_BY, "rate", node, "person", p.person),
        ])?;
        Ok(Self::rate_dto(&rec))
    }
}

// --- rates by type of work ---------------------------------------------------

fn clean_class(name: &str) -> SesResult<String> {
    let name = name.trim();
    if name.chars().count() > 60 {
        return Err(SesError::Invalid(
            "Keep the type of work under 60 characters.".into(),
        ));
    }
    Ok(name.to_string())
}

fn check_cents(cents: i64) -> SesResult<()> {
    if cents <= 0 {
        return Err(SesError::Invalid("A rate must be more than zero.".into()));
    }
    if cents > 1_000_000 {
        return Err(SesError::Invalid(
            "That hourly rate is too high to be right.".into(),
        ));
    }
    Ok(())
}

impl InvoiceService {
    fn schedule_rec(&self) -> SesResult<(Option<NodeRef>, ScheduleRec)> {
        let mut found = ScheduleRec::list(&*self.graph)?;
        found.sort_by_key(|(n, r)| (r.updated_at, *n));
        match found.pop() {
            Some((n, mut r)) => {
                // A renamed type of work (ADR 0063) reads as its new name and
                // keeps its rate; a schedule naming both keeps the first.
                let mut seen: Vec<String> = Vec::new();
                r.classes.retain_mut(|c| {
                    c.name = current_work_name(&c.name);
                    let key = c.name.to_ascii_lowercase();
                    if seen.contains(&key) {
                        return false;
                    }
                    seen.push(key);
                    true
                });
                Ok((Some(n), r))
            }
            None => Ok((
                None,
                ScheduleRec {
                    classes: STANDARD_RATE_CLASSES
                        .iter()
                        .map(|c| ClassRec {
                            name: (*c).to_string(),
                            cents: None,
                        })
                        .collect(),
                    ..Default::default()
                },
            )),
        }
    }

    fn schedule_dto(rec: &ScheduleRec) -> RateSchedule {
        RateSchedule {
            classes: rec
                .classes
                .iter()
                .map(|c| RateClass {
                    name: c.name.clone(),
                    hourly_rate: c.cents.map(from_cents),
                })
                .collect(),
            updated_at: rec.updated_at,
            version: 0,
        }
    }

    fn schedule_now(&self) -> SesResult<RateSchedule> {
        let (node, rec) = self.schedule_rec()?;
        let mut dto = Self::schedule_dto(&rec);
        dto.version = match node {
            Some(n) => self.graph.version(&n)?,
            None => 0,
        };
        Ok(dto)
    }

    /// Names of the types of work, for anyone choosing one on a card. No
    /// money is shown, so everyone may read it.
    pub fn rate_class_names(&self) -> SesResult<Vec<String>> {
        Ok(self
            .schedule_rec()?
            .1
            .classes
            .into_iter()
            .map(|c| c.name)
            .collect())
    }

    pub fn rate_schedule(&self, p: &Principal) -> SesResult<RateSchedule> {
        Self::require_view(p)?;
        let _lock = self.graph.command();
        self.schedule_now()
    }

    /// Replace the office schedule. Removing a type does not change time
    /// already tagged with it; such time falls back to the project default.
    pub fn set_rate_schedule(&self, p: &Principal, body: RateSchedule) -> SesResult<RateSchedule> {
        self.set_rate_schedule_at(p, body, ses_ports::ExpectVersion::default())
    }

    /// [`Self::set_rate_schedule`], refused with 409 when the schedule is no
    /// longer at the version the caller loaded.
    pub fn set_rate_schedule_at(
        &self,
        p: &Principal,
        body: RateSchedule,
        expect: ses_ports::ExpectVersion,
    ) -> SesResult<RateSchedule> {
        Self::require_manage(p)?;
        let _lock = self.graph.command();
        let mut seen = std::collections::BTreeSet::new();
        let mut classes = Vec::new();
        for c in body.classes {
            let name = clean_class(&c.name)?;
            if name.is_empty() {
                continue;
            }
            if !seen.insert(name.to_ascii_lowercase()) {
                return Err(SesError::Invalid(format!("\"{name}\" is listed twice.")));
            }
            let cents = match c.hourly_rate {
                Some(r) => {
                    let cents = to_cents(r, "The rate")?;
                    check_cents(cents)?;
                    Some(cents)
                }
                None => None,
            };
            classes.push(ClassRec { name, cents });
        }
        let (node, _) = self.schedule_rec()?;
        let node = match node {
            Some(n) => n,
            None => self.graph.alloc_node(spaces::RATE_SCHEDULE)?,
        };
        let rec = ScheduleRec {
            classes,
            updated_by: Some(p.person),
            updated_at: now_ms(),
        };
        let mut ops: Vec<Op> = expect.op(node).into_iter().collect();
        ops.push(rec.body_op(node)?);
        for e in self.graph.edges_at(&node, Some(refs::UPDATED_BY))? {
            ops.push(Op::Unlink(e.id));
        }
        ops.push(link(refs::UPDATED_BY, "schedule", node, "person", p.person));
        self.graph.apply(ops)?;
        let dto = self.schedule_now()?;
        Ok(dto)
    }

    /// The newest rate this project set for one type of work (a cleared one
    /// counts as none).
    fn project_class_cents(&self, project: NodeRef) -> SesResult<HashMap<String, (String, i64)>> {
        let mut latest: HashMap<String, (i64, NodeRef, i64, String)> = HashMap::new();
        for edge in self.graph.edges_at(&project, Some(kinds::RATE))? {
            let Some(node) = edge.role("rate") else {
                continue;
            };
            if let Some(rec) = RateRec::read(&*self.graph, node)?
                && !rec.class.is_empty()
            {
                let name = current_work_name(&rec.class);
                let key = name.to_ascii_lowercase();
                let newer = latest
                    .get(&key)
                    .map(|(at, n, _, _)| (rec.created_at, node) > (*at, *n))
                    .unwrap_or(true);
                if newer {
                    latest.insert(key, (rec.created_at, node, rec.cents, name));
                }
            }
        }
        Ok(latest
            .into_iter()
            .filter(|(_, (_, _, c, _))| *c > 0)
            .map(|(k, (_, _, c, name))| (k, (name, c)))
            .collect())
    }

    /// Everything that prices a project's time, without a permission check
    /// (invoicing uses it after its own).
    pub(super) fn rates_of(&self, project: NodeRef) -> SesResult<ProjectRates> {
        let default = self.latest_rate(project)?.map(|(_, r)| from_cents(r.cents));
        let overrides = self.project_class_cents(project)?;
        let (_, schedule) = self.schedule_rec()?;
        let mut classes: Vec<ProjectRateLine> = schedule
            .classes
            .iter()
            .map(|c| {
                let office = c.cents.map(from_cents);
                let project = overrides
                    .get(&c.name.to_ascii_lowercase())
                    .map(|(_, c)| from_cents(*c));
                ProjectRateLine {
                    class: c.name.clone(),
                    office,
                    project,
                    effective: project.or(office).or(default),
                }
            })
            .collect();
        // A project may keep a rate for a type the office has since dropped.
        for (name, c) in overrides.values() {
            if !classes.iter().any(|l| l.class.eq_ignore_ascii_case(name)) {
                classes.push(ProjectRateLine {
                    class: name.clone(),
                    office: None,
                    project: Some(from_cents(*c)),
                    effective: Some(from_cents(*c)),
                });
            }
        }
        Ok(ProjectRates {
            project,
            default,
            classes,
        })
    }

    pub fn project_rates(&self, p: &Principal, project: NodeRef) -> SesResult<ProjectRates> {
        Self::require_view(p)?;
        self.projects.project_info(project)?;
        self.rates_of(project)
    }

    /// What an hour of each `(project, type of work)` is billed at, in the
    /// order asked; empty where nobody set a rate. For the amount beside a
    /// timer (ADR 0135). Rates are money, so this needs the same right as
    /// reading any other rate.
    pub fn rates_for(
        &self,
        p: &Principal,
        asks: &[RateAsk],
    ) -> SesResult<Vec<Option<Decimal>>> {
        Self::require_view(p)?;
        let mut known: HashMap<NodeRef, ProjectRates> = HashMap::new();
        asks.iter()
            .take(200)
            .map(|a| {
                if !known.contains_key(&a.project) {
                    known.insert(a.project, self.rates_of(a.project)?);
                }
                Ok(resolve_rate(&known[&a.project], &a.class))
            })
            .collect()
    }

    /// Stop overriding the office rate for one type of work on a project.
    pub fn clear_class_rate(
        &self,
        p: &Principal,
        project: NodeRef,
        class: &str,
    ) -> SesResult<ProjectRates> {
        Self::require_manage(p)?;
        let class = clean_class(class)?;
        if class.is_empty() {
            return Err(SesError::Invalid(
                "Name the type of work whose rate to clear.".into(),
            ));
        }
        self.projects.project_info(project)?;
        let node = self.graph.alloc_node(spaces::RATE)?;
        let rec = RateRec {
            project,
            cents: 0,
            set_by: p.person,
            created_at: now_ms(),
            class,
        };
        self.graph.apply(vec![
            rec.body_op(node)?,
            link(kinds::RATE, "rate", node, "project", project),
            link(refs::SET_BY, "rate", node, "person", p.person),
        ])?;
        self.rates_of(project)
    }
}
