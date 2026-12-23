//! Checking a calculator until it is proven (ADR 0131): the rules are in
//! `ses_book::audit`; here is what they are asked about. A *sheet* is a run,
//! or a project for the criteria sheets (each project has one of each).

use ses_calc::fingerprint;
use ses_ports::{GraphExt, NodeRef, Principal, SesError, SesResult, spaces};

use super::AnalysisService;
use super::criteria::load_criteria;
use crate::dto::*;
use crate::kinds;

pub(super) fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A saved sheet as the audit sees it.
struct Saved {
    title: String,
    fingerprint: String,
    /// Who wrote it, where one person did.
    author: Option<NodeRef>,
}

impl AnalysisService {
    pub(super) fn major(&self, method: &str) -> u32 {
        self.calcs.registry().get(method).map(|m| m.version().major.into()).unwrap_or_default()
    }

    /// Any engineer may mark a calculator proven once two engineers agree
    /// on every point, or take it back with a reason.
    pub fn set_proven(&self, p: &Principal, method: &str, input: ProvenInput) -> SesResult<BookView> {
        engineer(p)?;
        let book = self.book(method)?;
        let who = (p.person, p.name.as_str());
        ses_book::audit::set_proven(self.graph.as_ref(), &book, self.major(method), input.on, &input.note, who, now())?;
        self.book(method)
    }

    pub fn sheet_audit(&self, p: &Principal, method: &str, sheet: NodeRef) -> SesResult<SheetAudit> {
        let saved = self.saved_sheet(p, method, sheet)?;
        Ok(SheetAudit {
            proven: self.book(method)?.proven.is_some(),
            picked: ses_book::audit::picked(sheet, method),
            own: saved.author == Some(p.person),
            checks: ses_book::audit::sheet_checks(self.graph.as_ref(), sheet, method, &saved.fingerprint)?,
            fingerprint: saved.fingerprint,
        })
    }

    pub fn check_sheet(&self, p: &Principal, method: &str, sheet: NodeRef, input: SheetCheckInput) -> SesResult<SheetAudit> {
        engineer(p)?;
        let saved = self.saved_sheet(p, method, sheet)?;
        if saved.author == Some(p.person) {
            return Err(SesError::Forbidden("You wrote this sheet, so another engineer must check it.".into()));
        }
        let who = (p.person, p.name.as_str());
        ses_book::audit::record_sheet_check(self.graph.as_ref(), sheet, method, &saved.fingerprint, &input, who, now())?;
        self.sheet_audit(p, method, sheet)
    }

    /// Every sheet that was picked and still needs a check, in the projects
    /// `p` can open.
    pub fn picked_sheets(&self, p: &Principal) -> SesResult<Vec<PickedSheet>> {
        let mut open: Vec<(String, String)> = Vec::new();
        for b in self.books()? {
            if b.proven.is_none() {
                let name = self.calcs.registry().get(&b.method).map(|m| m.name().to_string()).unwrap_or(b.title);
                open.push((b.method, name));
            }
        }
        let mut out = Vec::new();
        for (project, _) in self.graph.list(spaces::PROJECT)? {
            if self.check_project_access(p, project, false).is_err() {
                continue;
            }
            let mut sheets: Vec<(NodeRef, String)> = Vec::new();
            if self.graph.follow(&project, kinds::CRITERIA, "criteria")?.is_some() {
                sheets.extend(open.iter().filter(|(m, _)| is_criteria(m)).map(|(m, _)| (project, m.clone())));
            }
            for run in self.calcs.list(p, project)? {
                sheets.push((run.id, run.method));
            }
            for (sheet, method) in sheets {
                let Some((_, name)) = open.iter().find(|(m, _)| *m == method) else { continue };
                if !ses_book::audit::picked(sheet, &method) {
                    continue;
                }
                // One sheet that cannot be read must not hide the others.
                let (Ok(saved), Ok(a)) = (self.saved_sheet(p, &method, sheet), self.sheet_audit(p, &method, sheet)) else { continue };
                if a.wanted() {
                    out.push(PickedSheet {
                        project,
                        sheet,
                        method_name: name.clone(),
                        title: saved.title,
                        own: a.own,
                        disputed: a.checks.iter().any(|c| !c.stale && !c.agrees),
                        method,
                    });
                }
            }
        }
        Ok(out)
    }

    fn saved_sheet(&self, p: &Principal, method: &str, sheet: NodeRef) -> SesResult<Saved> {
        if sheet.space != spaces::PROJECT.id {
            let run = self.calcs.get(p, sheet)?;
            if run.method != method {
                return Err(SesError::NotFound("That sheet is another calculator's.".into()));
            }
            return Ok(Saved { title: run.title, fingerprint: run.fingerprint, author: Some(run.author) });
        }
        self.check_project_access(p, sheet, false)?;
        let m = self
            .calcs
            .registry()
            .get(method)
            .filter(|_| is_criteria(method))
            .ok_or_else(|| SesError::NotFound("That sheet does not belong to a project.".into()))?;
        let c = load_criteria(self.graph.as_ref(), sheet)?;
        // The sheet's own values, so a change on the snow sheet does not ask
        // for the seismic sheet to be checked again.
        let shown = match ses_criteria::criteria_work(method, &c) {
            Some(Ok(w)) => serde_json::json!(format!("{:?}", (&w.pods, &w.tables))),
            _ => serde_json::to_value(&c).unwrap_or_default(),
        };
        Ok(Saved {
            title: m.name().to_string(),
            fingerprint: fingerprint(method, m.version(), &shown, &Default::default()),
            // Everyone on the project writes the criteria.
            author: None,
        })
    }
}

fn is_criteria(method: &str) -> bool {
    ses_criteria::criteria_work(method, &Default::default()).is_some()
}

fn engineer(p: &Principal) -> SesResult<()> {
    if p.can_run_analysis() { Ok(()) } else { Err(SesError::Forbidden("Only engineers can audit.".into())) }
}
