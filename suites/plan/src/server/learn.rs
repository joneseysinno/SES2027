//! Trying a workflow on past jobs, what its steps took, and passing it to
//! another company as a file.
//!
//! These answers are about work, never about people: hours are summed over a
//! step, and a file holds steps and words only.

use std::collections::{BTreeMap, BTreeSet};

use ses_ports::{NodeRef, Principal, ProjectSummary, SesError, SesResult, WorkTask};

use super::flow::Signals;
use super::service::{ItemRec, PlanService};
use crate::dto::*;
use crate::flow::asks;

/// Most past jobs one answer looks at, newest first.
const MOST_JOBS: usize = 25;

struct PastJob {
    project: ProjectSummary,
    category: String,
    updated_at: i64,
    cards: Vec<(ItemRec, WorkTask)>,
    /// Minutes recorded, by task.
    time: BTreeMap<NodeRef, u32>,
    /// The runs that came from the template asked about.
    runs: BTreeSet<u32>,
}

impl PastJob {
    /// The job's cards for `step`: by the step's key where the job was laid
    /// out from this workflow, by name elsewhere.
    fn cards_of<'a>(&'a self, step: &'a TemplateTask) -> impl Iterator<Item = &'a (ItemRec, WorkTask)> {
        self.cards.iter().filter(move |(i, t)| {
            let ours = i.more.run.is_some_and(|r| self.runs.contains(&r));
            if ours { i.more.step == step.key } else { same_name(&t.name, &step.name) }
        })
    }
}

fn same_name(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
    };
    words(a) == words(b)
}

impl PlanService {
    /// Jobs with work done on them that `p` may see, newest first.
    fn past_jobs(&self, p: &Principal, template: Option<NodeRef>) -> SesResult<Vec<PastJob>> {
        let mut out = Vec::new();
        for project in self.work.projects()? {
            if !self.work.access(p, project.id)?.read {
                continue;
            }
            let (_, rec) = self.plan_or_new(project.id)?;
            let tasks = self.work.tasks(project.id)?;
            if rec.items.is_empty() || !tasks.iter().any(|t| t.done) {
                continue;
            }
            let mut time: BTreeMap<NodeRef, u32> = BTreeMap::new();
            for t in self.work.time_on_tasks(project.id)? {
                *time.entry(t.task).or_default() += t.minutes;
            }
            out.push(PastJob {
                category: self.work.basics(project.id)?.category,
                updated_at: rec.items.iter().filter_map(|i| i.done_at).max().unwrap_or(rec.updated_at),
                cards: self.joined(&rec, &tasks),
                time,
                runs: rec.runs.iter().filter(|r| Some(r.template) == template).map(|r| r.run).collect(),
                project,
            });
        }
        out.sort_by_key(|j| std::cmp::Reverse(j.updated_at));
        Ok(out)
    }

    /// How a workflow would have fitted past jobs.
    pub fn replay(&self, p: &Principal, req: TryWorkflow) -> SesResult<Vec<ReplayJob>> {
        let mut out = Vec::new();
        for job in self.past_jobs(p, req.template)?.into_iter().take(MOST_JOBS) {
            let basics = self.work.basics(job.project.id)?;
            let mut signals = Signals::default();
            let mut used: BTreeSet<NodeRef> = BTreeSet::new();
            let mut r = ReplayJob {
                project: job.project.clone(),
                finished: job.cards.iter().all(|(i, t)| t.done || i.more.retired),
                matched: 0,
                extra: Vec::new(),
                unused: Vec::new(),
                not_needed: Vec::new(),
                unproven: Vec::new(),
                planned_minutes: 0,
                actual_minutes: 0,
            };
            for step in &req.body.tasks {
                let cards: Vec<&WorkTask> = job.cards_of(step).map(|(_, t)| t).collect();
                if cards.is_empty() {
                    if !step.rule.applies(&basics) {
                        r.not_needed.push(step.name.clone());
                    } else if step.rule.laid_out() {
                        r.unused.push(step.name.clone());
                    }
                    continue;
                }
                r.matched += 1;
                r.planned_minutes += step.hours * 60 * cards.len() as u32;
                for t in &cards {
                    used.insert(t.id);
                    r.actual_minutes += job.time.get(&t.id).copied().unwrap_or(0);
                }
                let finished = cards.iter().all(|t| t.done);
                if finished
                    && step.rule.done_when.iter().any(|n| !signals.get(self, job.project.id, n).met)
                {
                    r.unproven.push(step.name.clone());
                }
            }
            r.extra = job.cards.iter().filter(|(_, t)| !used.contains(&t.id)).map(|(_, t)| t.name.clone()).collect();
            // A job it has nothing in common with says nothing about it.
            if r.matched > 0 {
                out.push(r);
            }
        }
        Ok(out)
    }

    /// What each step took on finished jobs.
    pub fn estimates(&self, p: &Principal, req: TryWorkflow) -> SesResult<Vec<Estimate>> {
        let jobs = self.past_jobs(p, req.template)?;
        let mut out = Vec::new();
        for step in &req.body.tasks {
            // Newest first, like the jobs.
            let took: Vec<(&PastJob, u32)> = jobs
                .iter()
                .filter_map(|j| {
                    let done: Vec<&WorkTask> = j.cards_of(step).map(|(_, t)| t).filter(|t| t.done).collect();
                    let sum: u32 = done.iter().filter_map(|t| j.time.get(&t.id)).sum();
                    (sum > 0).then(|| (j, sum / done.len() as u32))
                })
                .take(MOST_JOBS)
                .collect();
            let mut m: Vec<u32> = took.iter().map(|(_, m)| *m).collect();
            m.sort_unstable();
            let (Some(low), Some(high)) = (m.first(), m.last()) else {
                continue;
            };
            let kind = req.body.category.trim();
            out.push(Estimate {
                step: step.key.clone(),
                jobs: m.len() as u32,
                low: *low,
                typical: m[m.len() / 2],
                high: *high,
                closest: took
                    .iter()
                    .find(|(j, _)| !kind.is_empty() && j.category.trim().eq_ignore_ascii_case(kind))
                    .map(|(j, m)| (j.project.code.clone(), *m)),
            });
        }
        Ok(out)
    }

    /// The workflow as a file, with the projects its words mention.
    pub fn export_template(&self, p: &Principal, id: NodeRef) -> SesResult<ExportDto> {
        let body = self.get_template(p, id)?.body;
        let catalog = self.catalog();
        let needs = named_signals(&body);
        let requests = named_requests(&body);
        let words = {
            let mut w = vec![body.name.clone(), body.description.clone(), body.category.clone()];
            w.extend(body.phases.iter().map(|x| x.name.clone()));
            for t in &body.tasks {
                w.extend([t.name.clone(), t.description.clone(), t.department.clone(), t.rate_class.clone()]);
                w.extend(t.checklist.iter().cloned());
                w.extend(t.rule.when.iter().map(|c| c.value.clone()));
                w.extend(t.rule.done_when.iter().chain(&t.rule.repeat).map(|n| n.detail.clone()));
            }
            w.join("\n").to_lowercase()
        };
        let mut mentions = Vec::new();
        for project in self.work.projects()? {
            let said = |s: &str| {
                let s = s.trim().to_lowercase();
                s.chars().count() >= 4 && words.contains(&s)
            };
            if said(&project.code) || said(&project.name) {
                mentions.push(format!("{} {}", project.code, project.name));
            }
        }
        Ok(ExportDto {
            package: WorkflowPackage {
                format: WorkflowPackage::FORMAT.into(),
                signals: catalog.signals.into_iter().filter(|s| needs.contains(&s.id)).collect(),
                requests: catalog.requests.into_iter().filter(|r| requests.contains(&r.id)).collect(),
                body,
            },
            mentions,
        })
    }

    /// Bring a workflow in from a file, as a new one of `owner`.
    pub fn import_template(&self, p: &Principal, req: ImportPackage) -> SesResult<Imported> {
        if req.package.format != WorkflowPackage::FORMAT {
            return Err(SesError::Invalid("That file is not a workflow this version can read".into()));
        }
        let have = self.catalog();
        let body = &req.package.body;
        let mut missing = Vec::new();
        for id in named_signals(body) {
            if !have.signals.iter().any(|s| s.id == id) {
                let said = req.package.signals.iter().find(|s| s.id == id);
                missing.push(said.map_or(id, |s| format!("{} ({})", s.label, s.suite)));
            }
        }
        for id in named_requests(body) {
            if !have.requests.iter().any(|r| r.id == id) {
                let said = req.package.requests.iter().find(|r| r.id == id);
                missing.push(said.map_or(id, |r| format!("{} ({})", r.label, r.suite)));
            }
        }
        let template = self.create_owned(p, req.package.body, req.owner)?;
        Ok(Imported { template, missing })
    }
}

fn named_signals(body: &TemplateBody) -> BTreeSet<String> {
    body.tasks
        .iter()
        .flat_map(|t| t.rule.done_when.iter().chain(&t.rule.repeat))
        .map(|n| n.signal.clone())
        .collect()
}

fn named_requests(body: &TemplateBody) -> BTreeSet<String> {
    body.tasks
        .iter()
        .flat_map(|t| &t.rule.then)
        .map(|t| t.ask.clone())
        .filter(|a| ![asks::ASSIGN, asks::REMIND, asks::FINISH].contains(&a.as_str()))
        .collect()
}
